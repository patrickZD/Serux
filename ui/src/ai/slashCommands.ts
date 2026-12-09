// The `/` commands of the chat box (T79, DESIGN.md 4.9.13). All are local: none is
// sent to the model, written to `chat.jsonl` or audited. A Skill (`/<name>`, T163) is not one
// of them: it is its own group in the menu (`skills.ts`) and its message is sent like any other.

export type CommandName = "resume" | "new" | "model" | "stop" | "aside" | "skills" | "help";

export interface SlashCommand {
  name: CommandName;
  /** i18n key of the one-line description. */
  descKey: string;
}

/** In menu order. */
export const COMMANDS: readonly SlashCommand[] = [
  { name: "resume", descKey: "ai.slash.resume" },
  { name: "new", descKey: "ai.slash.new" },
  { name: "model", descKey: "ai.slash.model" },
  { name: "stop", descKey: "ai.slash.stop" },
  { name: "aside", descKey: "ai.slash.aside" },
  { name: "skills", descKey: "ai.slash.skills" },
  { name: "help", descKey: "ai.slash.help" },
];

function known(word: string): SlashCommand | undefined {
  const lower = word.toLowerCase();
  return COMMANDS.find((c) => c.name === lower);
}

/**
 * The commands the menu lists, or `null` when it is closed. It is open while the
 * text before the cursor is a slash and a word with no whitespace in it; names
 * that start with the word come first, and only when none does, names that
 * contain it.
 */
export function menuItems(draft: string, cursor: number): readonly SlashCommand[] | null {
  const before = draft.slice(0, cursor);
  if (!/^\/\S*$/.test(before)) {
    return null;
  }
  const word = before.slice(1).toLowerCase();
  const starts = COMMANDS.filter((c) => c.name.startsWith(word));
  const found = starts.length > 0 ? starts : COMMANDS.filter((c) => c.name.includes(word));
  return found.length > 0 ? found : null;
}

export type Submit =
  | { kind: "empty" }
  | { kind: "command"; name: CommandName; arg: string }
  | { kind: "skill"; name: string; text: string }
  | { kind: "unknown"; word: string }
  | { kind: "text"; text: string };

/**
 * What Enter does with the box. Text with whitespace in front is a plain message
 * (the way to ask about `/etc/hosts`); the whitespace is dropped. A single
 * unknown `/word` is not sent. More than one word whose first is unknown is a
 * message. With the names of the Skills that can be loaded, `/<name> words` is a message sent with
 * that Skill (the words may be none); a local command of the same name still wins.
 */
export function parseSubmit(draft: string, skills: readonly string[] = []): Submit {
  if (draft.trim() === "") {
    return { kind: "empty" };
  }
  if (!draft.startsWith("/")) {
    return { kind: "text", text: draft.trimStart() };
  }
  const match = /^(\S+)(?:\s+([\s\S]*))?$/.exec(draft);
  const word = match?.[1] ?? draft;
  const rest = (match?.[2] ?? "").trim();
  const command = known(word.slice(1));
  if (command !== undefined) {
    return { kind: "command", name: command.name, arg: rest };
  }
  const skill = word.slice(1);
  if (skills.includes(skill)) {
    return { kind: "skill", name: skill, text: rest };
  }
  return /\s/.test(draft.trim()) ? { kind: "text", text: draft } : { kind: "unknown", word };
}
