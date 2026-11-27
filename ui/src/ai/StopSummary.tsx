import { useTranslation } from "react-i18next";

import type { StopItem } from "./api";

const GROUPS = ["executed", "not_executed", "unknown"] as const;

/**
 * What the turn did when it was stopped (DESIGN.md 4.7.5): what ran, what did
 * not, and what nobody knows. The commands are text (RL-15). It stays until the
 * next message.
 */
export function StopSummary({ items }: { items: readonly StopItem[] }) {
  const { t } = useTranslation();
  return (
    <section className="srx-ai__stopsum" role="region" aria-label={t("ai.stopList.title")}>
      <div className="srx-ai__stopsum-hd">{t("ai.stopList.title")}</div>
      {GROUPS.map((group) => {
        const rows = items.filter((i) => i.group === group);
        return rows.length === 0 ? null : (
          <div key={group} className={`srx-ai__stopsum-grp srx-ai__stopsum-grp--${group}`}>
            <div className="srx-ai__stopsum-lb">{t(`ai.stopList.${group}`)}</div>
            <ul>
              {rows.map((row, i) => (
                <li key={`${i}-${row.command}`}>
                  <code>{row.command}</code>
                </li>
              ))}
            </ul>
          </div>
        );
      })}
    </section>
  );
}
