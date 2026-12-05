// What the what's-new carousel shows for each version (DESIGN.md 3.1.13). The
// text is in the i18n files; this file lists which pages a version has and when
// the carousel opens. Nothing here is fetched: it ships inside the app.

/** The picture drawn for a page, one per page. */
export type ArtId = "ai" | "ask" | "history" | "redact" | "web" | "choose" | "local" | "run" | "stop" | "proxy" | "chats" | "question" | "skill";

/** Which part of the settings the last page's button opens. */
export type WhatsNewEntry = "endpoints" | "search";

export interface WhatsNewPage {
  id: string;
  art: ArtId;
}

export interface WhatsNewRelease {
  /** The app version these pages introduce, as written in `package.json`. */
  version: string;
  /** The i18n group under `whatsNew` that holds this release's page text. */
  textKey: string;
  /** Two to five pages; the last one ends with "Get started". */
  pages: readonly WhatsNewPage[];
  /**
   * The settings part the last page offers: the thing this version most needs set
   * up. A version that needs nothing set up leaves it out and the last page has
   * only "Get started".
   */
  entry?: WhatsNewEntry;
}

/** How long a page stays before the next one, when nothing stops the turning. */
export const PAGE_MS = 8000;

const RELEASES: readonly WhatsNewRelease[] = [
  {
    version: "0.2.0",
    textKey: "v02",
    entry: "endpoints",
    pages: [
      { id: "ai", art: "ai" },
      { id: "ask", art: "ask" },
      { id: "history", art: "history" },
      { id: "redact", art: "redact" },
    ],
  },
  {
    version: "0.2.1",
    textKey: "v021",
    entry: "search",
    pages: [
      { id: "web", art: "web" },
      { id: "choose", art: "choose" },
    ],
  },
  {
    version: "0.2.5",
    textKey: "v025",
    pages: [{ id: "local", art: "local" }],
  },
  {
    version: "0.3.0",
    textKey: "v03",
    entry: "search",
    pages: [
      { id: "run", art: "run" },
      { id: "stop", art: "stop" },
      { id: "proxy", art: "proxy" },
    ],
  },
  {
    version: "0.3.1",
    textKey: "v031",
    pages: [
      { id: "chats", art: "chats" },
      { id: "question", art: "question" },
      { id: "skill", art: "skill" },
    ],
  },
];

/** The pages for a version, or `undefined` when it has no prepared content. */
export function whatsNewFor(version: string): WhatsNewRelease | undefined {
  return RELEASES.find((r) => r.version === version);
}

/** Whether the carousel opens by itself: the version has pages and was not seen. */
export function shouldShowWhatsNew(version: string, seen: string | null | undefined): boolean {
  return whatsNewFor(version) !== undefined && seen !== version;
}

/** The i18n keys of one page's title and body. */
export function pageTextKeys(version: string, pageId: string): { title: string; body: string } {
  const base = `whatsNew.${whatsNewFor(version)?.textKey ?? ""}.${pageId}`;
  return { title: `${base}.title`, body: `${base}.body` };
}
