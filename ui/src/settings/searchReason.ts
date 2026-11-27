import type { TFunction } from "i18next";

// The backend gives a reason as an English sentence that names a setting. The
// window says it in its own words and never shows the sentence itself, which
// could carry text the person typed (DESIGN.md 4.10.4).
interface Rule {
  pattern: RegExp;
  key: string;
}

const RULES: readonly Rule[] = [
  { pattern: /^name must be 1 to (\d+) characters$/, key: "name" },
  { pattern: /^base_url is required/, key: "baseUrlRequired" },
  { pattern: /^base_url applies to searxng only/, key: "baseUrlFixed" },
  { pattern: /^base_url must be /, key: "baseUrl" },
  { pattern: /^key_ref is required/, key: "keyRequired" },
  { pattern: /^key_ref must be /, key: "keyRef" },
  { pattern: /^proxy must look like /, key: "proxy" },
  { pattern: /^allowed_domains: .* is not accepted$/, key: "domain" },
  { pattern: /^allow_private_hosts: .* is not accepted$/, key: "host" },
  { pattern: /^(allowed_domains|allow_private_hosts): .* appears twice$/, key: "duplicate" },
  { pattern: /appears twice$/, key: "duplicateId" },
];

/** The part after a whole-file check's `service "id": ` prefix. */
function withoutPrefix(message: string): string {
  return message.replace(/^service "[^"]*":\s*/, "").trim();
}

export function searchReason(t: TFunction, raw: string): string {
  const message = withoutPrefix(raw);
  for (const { pattern, key } of RULES) {
    const hit = pattern.exec(message);
    if (hit !== null) {
      return t(`webSearch.reasons.${key}`, { a: hit[1] });
    }
  }
  return t("webSearch.reasons.other");
}
