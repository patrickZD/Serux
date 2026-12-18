// Skill draft memory and small helpers (T195, DESIGN.md 4.9.7, ADR-0074).
// Drafts live in the window's memory only, by conversation id: switching tabs
// keeps them, deleting the conversation or quitting the app does not (D7).
import type { SkillExportTarget } from "./api";

/** What the drawer keeps for one conversation. */
export interface DraftMemo {
  /** The editor text: the exact bytes a save writes. */
  text: string;
  /** The text as last generated or saved; `text !== clean` means unsaved edits. */
  clean: string;
  /** The name the text was saved as, or `null` when it is not saved. */
  savedName: string | null;
}

const memos = new Map<string, DraftMemo>();

/** The draft of a conversation, or `null` when no drawer was opened for it yet. */
export function draftMemo(conversationId: string): DraftMemo | null {
  return memos.get(conversationId) ?? null;
}

export function putDraftMemo(conversationId: string, memo: DraftMemo): void {
  memos.set(conversationId, memo);
}

export function dropDraftMemo(conversationId: string): void {
  memos.delete(conversationId);
}

/** Tests start with no drafts; the app never clears the whole map. */
export function resetDraftMemos(): void {
  memos.clear();
}

/** Export starts only from a saved text with no edits after the save (ADR-0074 D21). */
export function exportable(memo: DraftMemo): boolean {
  return memo.savedName !== null && memo.text === memo.clean;
}

/** The export targets, in the order the menu lists them (ADR-0074 D22). */
export const EXPORT_TARGETS: readonly SkillExportTarget[] = ["claude-code", "codex", "cursor", "folder"];

/** A SKILL.md split into its leading YAML frontmatter and the Markdown body. */
export interface SkillParts {
  /** The lines between the two `---` fences, or `null` when there is no closed block. */
  front: string | null;
  body: string;
}

/**
 * Splits the leading frontmatter for the preview (ADR-0074 D6). The fences stay
 * out of the body so the Markdown view does not draw them as rules. An unclosed
 * fence is not frontmatter and stays in the body as typed.
 */
export function splitFrontmatter(text: string): SkillParts {
  const lines = text.split("\n");
  if ((lines[0] ?? "").trim() !== "---") {
    return { front: null, body: text };
  }
  for (let i = 1; i < lines.length; i += 1) {
    if ((lines[i] ?? "").trim() === "---") {
      return { front: lines.slice(1, i).join("\n"), body: lines.slice(i + 1).join("\n") };
    }
  }
  return { front: null, body: text };
}
