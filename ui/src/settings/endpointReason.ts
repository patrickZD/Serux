import type { TFunction } from "i18next";

// The reasons `Endpoint::validate` gives (crates/serux-store/src/endpoints.rs) are fixed English
// sentences that start with the key they are about. The window does not show them: it says
// the same thing in its own words (RL-19), and for a reason it does not know it names the
// setting and nothing else, so no English sentence ever lands in front of the person.

interface Rule {
  pattern: RegExp;
  key: string;
}

const RULES: readonly Rule[] = [
  { pattern: /^model must not be empty$/, key: "model" },
  { pattern: /^name must be 1 to (\d+) characters$/, key: "name" },
  { pattern: /^base_url must be /, key: "baseUrl" },
  { pattern: /^proxy must look like /, key: "proxy" },
  { pattern: /^effort applies to anthropic endpoints only$/, key: "effort" },
  { pattern: /^compat applies to anthropic endpoints only$/, key: "compat" },
  { pattern: /^fallbacks applies to anthropic endpoints only$/, key: "fallbacks" },
  { pattern: /^context_tokens applies to openai endpoints only$/, key: "contextOnly" },
  { pattern: /^context_tokens must be (\d+) to (\d+)$/, key: "contextRange" },
  { pattern: /^key_ref must be /, key: "keyRef" },
];

/** The part after a whole-file check's `endpoint "id": ` prefix. */
function withoutPrefix(message: string): string {
  return message.replace(/^endpoint "[^"]*":\s*/, "").trim();
}

/** The setting a reason starts with, when it looks like one (`some_key must ...`). */
function leadingKey(message: string): string | null {
  const word = /^([a-z][a-z0-9_]*)\b/.exec(message)?.[1];
  return word ?? null;
}

export function endpointReason(t: TFunction, raw: string): string {
  const message = withoutPrefix(raw);
  for (const { pattern, key } of RULES) {
    const hit = pattern.exec(message);
    if (hit !== null) {
      return t(`endpoints.reasons.${key}`, { a: hit[1], b: hit[2] });
    }
  }
  const named = leadingKey(message);
  return named === null ? t("endpoints.reasons.other") : t("endpoints.reasons.unknownKey", { key: named });
}
