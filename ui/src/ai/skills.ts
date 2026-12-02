// The Skills the window lists (DESIGN.md 3.6, 4.9.5, 4.9.16, T163). They come from the backend's
// `ai_skills`; every text here is a file's content and is drawn as plain text (RL-15).
import { COMMANDS } from "./slashCommands";

export type SkillSource = "personal" | "builtin";

/** One Skill directory (`SkillView` in the backend). `problem` is a reason code when it cannot be loaded. */
export interface SkillView {
  name: string;
  source: SkillSource;
  version: string | null;
  description: string | null;
  problem: string | null;
}

/** The Skills the model can load: all that have no problem. */
export function loadable(skills: readonly SkillView[]): SkillView[] {
  return skills.filter((s) => s.problem === null);
}

function isLocalCommand(name: string): boolean {
  return COMMANDS.some((c) => c.name === name);
}

/**
 * The Skills the `/` menu lists below the local commands, or none when the menu is closed. A name
 * that is a local command is left out (only the model can load it); the match rule is the one of
 * the commands: names that start with the word first, and only when none does, names that contain it.
 */
export function menuSkills(draft: string, cursor: number, skills: readonly SkillView[]): SkillView[] {
  const before = draft.slice(0, cursor);
  if (!/^\/\S*$/.test(before)) {
    return [];
  }
  const word = before.slice(1).toLowerCase();
  const pool = loadable(skills).filter((s) => !isLocalCommand(s.name));
  const starts = pool.filter((s) => s.name.startsWith(word));
  return starts.length > 0 ? starts : pool.filter((s) => s.name.includes(word));
}

/** What a "Skill loaded" row says. */
export interface LoadedRow {
  name: string;
  version: string | null;
  source: SkillSource;
}

function asSource(text: string | undefined): SkillSource | null {
  return text === "personal" || text === "builtin" ? text : null;
}

/** The `skill_loaded` notice of a `/<name>` message: name, version (may be empty), source, tab-joined. */
export function loadedRowOfNotice(text: string): LoadedRow | null {
  const [name, version, source, ...extra] = text.split("\t");
  const known = asSource(source);
  if (name === undefined || name === "" || version === undefined || known === null || extra.length > 0) {
    return null;
  }
  return { name, version: version === "" ? null : version, source: known };
}

function attribute(head: string, key: string): string | null {
  const match = new RegExp(` ${key}="([^"]*)"`).exec(head);
  return match?.[1] ?? null;
}

/** The first line of a `load_skill` result, `<skill name=… version=… source=… untrusted="true">`. */
export function loadedRowOfResult(result: string | undefined): LoadedRow | null {
  if (result === undefined || !result.startsWith("<skill ")) {
    return null;
  }
  const head = result.split("\n", 1)[0] ?? "";
  if (!head.endsWith('untrusted="true">')) {
    return null;
  }
  const name = attribute(head, "name");
  const source = asSource(attribute(head, "source") ?? undefined);
  if (name === null || name === "" || source === null) {
    return null;
  }
  return { name, version: attribute(head, "version"), source };
}
