// Cards for attached files (DESIGN.md 3.6, 4.17.5, ADR-0064). The file is held by Rust; a card
// has the token, the name, the size, the number of lines and the first lines. Nothing here reads
// a file or sees a path.
import type { AttachedFile, AttachRefusal, AttachResult } from "./attachApi";
import type { ReferenceCard } from "./references";

/** The most files one message may carry, as `MAX_FILES` in the backend. */
export const MAX_FILES = 4;
/** The most images one message may carry, as `MAX_IMAGES` in the backend. */
export const MAX_IMAGES = 4;
/** The lines of the preview, and the most characters shown of one line. */
export const PREVIEW_LINES = 20;
export const PREVIEW_CHARS = 200;

/** A card for an image Rust registered: a thumbnail, the name and Remove; no lines, no size shown. */
export function imageCard(file: AttachedFile): ReferenceCard {
  return {
    id: `image#${file.id}`,
    deviceName: file.name,
    connection: "",
    fromLine: 0,
    count: 0,
    fromTime: "",
    toTime: "",
    bytes: file.size,
    lines: [],
    firstRow: "",
    image: { id: file.id, mediaType: file.mediaType ?? "" },
  };
}

/** A card for a file Rust registered. */
export function fileCard(file: AttachedFile): ReferenceCard {
  return {
    id: `file#${file.id}`,
    deviceName: file.name,
    connection: "",
    fromLine: 0,
    count: file.lines,
    fromTime: "",
    toTime: "",
    bytes: file.size,
    lines: file.head.slice(0, PREVIEW_LINES).map((l) => l.slice(0, PREVIEW_CHARS)),
    firstRow: "",
    file: { id: file.id },
  };
}

/** A card for a PDF Rust registered: the name and Remove; no lines and no preview (ADR-0070). */
export function pdfCard(file: AttachedFile): ReferenceCard {
  return {
    id: `pdf#${file.id}`,
    deviceName: file.name,
    connection: "",
    fromLine: 0,
    count: 0,
    fromTime: "",
    toTime: "",
    bytes: file.size,
    lines: [],
    firstRow: "",
    pdf: { id: file.id },
  };
}

/** What the person is told after an attempt; the first one is shown. */
export type AttachNote =
  | { kind: "refused"; name: string; reason: AttachRefusal; model: string }
  | { kind: "too_many" }
  | { kind: "too_many_images" };

export interface Merged {
  cards: ReferenceCard[];
  notes: AttachNote[];
}

function sameFile(a: ReferenceCard, b: ReferenceCard): boolean {
  return a.deviceName === b.deviceName && a.bytes === b.bytes;
}

/**
 * The cards after an attempt to attach. A file with the same name and size as a card is not
 * added twice, and a fifth file is refused; both leave the other files alone.
 */
export function mergeFiles(existing: readonly ReferenceCard[], result: AttachResult): Merged {
  const cards = [...existing];
  const notes: AttachNote[] = result.refused.map((r) => ({
    kind: "refused",
    name: r.name,
    reason: r.reason,
    model: r.model ?? "",
  }));
  for (const file of result.files) {
    if (file.kind === "image") {
      addImage(cards, notes, file);
      continue;
    }
    const card = file.kind === "pdf" ? pdfCard(file) : fileCard(file);
    // A PDF counts with the text files toward the limit; the same name and size is one card.
    const files = cards.filter((c) => c.file !== undefined || c.pdf !== undefined);
    if (files.some((c) => sameFile(c, card) && (c.pdf === undefined) === (card.pdf === undefined))) {
      continue;
    }
    if (files.length >= MAX_FILES) {
      notes.push({ kind: "too_many" });
      continue;
    }
    cards.push(card);
  }
  return { cards, notes };
}

/** An image is not added twice (same name and size), and a fifth one is refused. */
function addImage(cards: ReferenceCard[], notes: AttachNote[], file: AttachedFile): void {
  const card = imageCard(file);
  const images = cards.filter((c) => c.image !== undefined);
  if (images.some((c) => sameFile(c, card))) {
    return;
  }
  if (images.length >= MAX_IMAGES) {
    notes.push({ kind: "too_many_images" });
    return;
  }
  cards.push(card);
}
