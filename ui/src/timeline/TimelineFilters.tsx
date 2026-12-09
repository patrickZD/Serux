import { useTranslation } from "react-i18next";

import type { Source } from "./api";

export const SOURCE_KEYS: Source[] = ["input", "action", "output", "system"];

// Same colours as the rail dots of prototype figure 18 (`.tlv .rail b`).
const SOURCE_COLORS: Record<Source, string> = {
  input: "var(--srx-risk-r0)",
  action: "var(--srx-accent-primary)",
  output: "var(--srx-tag-teal)",
  system: "var(--srx-fg-muted)",
};

function Chip({ label, active, color, onClick }: { label: string; active: boolean; color?: string; onClick: () => void }) {
  return (
    <button type="button" className={`srx-tl__chip${active ? " srx-tl__chip--on" : ""}`} aria-pressed={active} onClick={onClick}>
      {color !== undefined && <span className="srx-tl__dot" style={{ backgroundColor: color }} />}
      {label}
    </button>
  );
}

export interface FiltersProps {
  /** Connection chips are drawn only when the panel has no fixed connection. */
  connections: string[] | null;
  selConnections: ReadonlySet<string>;
  selSources: ReadonlySet<Source>;
  query: string;
  onConnection: (id: string) => void;
  onSource: (source: Source) => void;
  onQuery: (query: string) => void;
}

export function TimelineFilters(p: FiltersProps) {
  const { t } = useTranslation();
  return (
    <div className="srx-tl__filters">
      {p.connections?.map((c) => (
        <Chip key={c} label={c} active={p.selConnections.size === 0 || p.selConnections.has(c)} onClick={() => p.onConnection(c)} />
      ))}
      {p.connections !== null && <span className="srx-tl__sep" />}
      {SOURCE_KEYS.map((s) => (
        <Chip key={s} label={t(`tl.source.${s}`)} active={p.selSources.has(s)} color={SOURCE_COLORS[s]} onClick={() => p.onSource(s)} />
      ))}
      <input
        type="search"
        className="srx-tl__search"
        placeholder={t("tl.search")}
        value={p.query}
        onChange={(e) => p.onQuery(e.target.value)}
        aria-label={t("tl.search")}
      />
    </div>
  );
}
