import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";
import type { ToolItem } from "./steps";
import { loadedRowOfNotice, loadedRowOfResult, type LoadedRow } from "./skills";

/** The fixed refusals of `load_skill`: `错误：<code>。…` (DESIGN.md 4.9.16). */
const REFUSAL_CODES = ["no_such_skill", "bad_path", "too_large", "not_text", "audit_failed"] as const;

function refusalCode(result: string | undefined): (typeof REFUSAL_CODES)[number] | null {
  const code = /^错误：([a-z_]+)。/.exec(result ?? "")?.[1];
  return REFUSAL_CODES.find((c) => c === code) ?? null;
}

/** The Skill name the model asked for, when its arguments are readable. */
function askedName(input: string): string | null {
  try {
    const parsed: unknown = JSON.parse(input);
    const name = typeof parsed === "object" && parsed !== null ? (parsed as { name?: unknown }).name : null;
    return typeof name === "string" && name !== "" ? name : null;
  } catch {
    // Still streaming in, or not JSON.
    return null;
  }
}

/**
 * The row of a loaded Skill (mockup figure 5 `skill-load`): the name, then the version and where
 * the Skill is from. It never shows the file; names and versions come from a file, so they are
 * text nodes (RL-15).
 */
function LoadedView({ row }: { row: LoadedRow }) {
  const { t } = useTranslation();
  return (
    <div className="srx-ai__skill">
      <span className="srx-ai__skill-ic">
        <Icon name="layers" size={12} />
      </span>
      <span className="srx-ai__skill-lb">
        {t("ai.skill.loaded")} <b>{row.name}</b>
      </span>
      <span className="srx-ai__skill-meta">
        {row.version !== null && <span>{`${t("ai.skill.version")} v${row.version} ·`}</span>}
        <span className="srx-ai__skill-scope">{t(`ai.skill.source.${row.source}`)}</span>
      </span>
    </div>
  );
}

/** A Skill the person chose with `/<name>`: the backend's `skill_loaded` notice. */
export function SkillNoticeRow({ text }: { text: string }) {
  const row = loadedRowOfNotice(text);
  return row === null ? null : <LoadedView row={row} />;
}

/** A `load_skill` call of the model: loading, loaded, or why it was not. */
export function SkillCallRow({ item }: { item: ToolItem }) {
  const { t } = useTranslation();
  const row = item.state === "done" ? loadedRowOfResult(item.result) : null;
  if (row !== null) {
    return <LoadedView row={row} />;
  }
  const name = askedName(item.input);
  const failed = item.state === "failed" || item.state === "done";
  const code = failed ? refusalCode(item.result) : null;
  return (
    <div className="srx-ai__skill srx-ai__skill--off" data-item={item.itemId}>
      <span className="srx-ai__skill-ic">
        <Icon name="layers" size={12} />
      </span>
      <span className="srx-ai__skill-lb">
        {t(failed ? "ai.skill.failed" : "ai.skill.loading")}
        {name !== null && (
          <>
            {" "}
            <b>{name}</b>
          </>
        )}
      </span>
      {code !== null && <span className="srx-ai__skill-meta">{t(`ai.skill.error.${code}`)}</span>}
    </div>
  );
}
