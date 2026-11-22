import "./shell.css";

import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";
import { Select } from "../theme/Select";
import {
  formatBytes,
  formatDuration,
  type ConnectionStats,
  type StatsStore,
} from "../terminal/connectionStats";
import type { Charset, ViewChoice } from "../terminal/ViewSwitch";
import type { ViewPrefs } from "../terminal/viewPrefs";
import type { SessionView } from "./api";
import { StatusDot } from "./StatusDot";

/** How often the time and the counters are read; they live outside React state. */
const REFRESH_MS = 500;

/** Re-renders on a timer while `on`, and gives the time of each render. */
function useClock(on: boolean): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!on) {
      return;
    }
    setNow(Date.now());
    const timer = window.setInterval(() => setNow(Date.now()), REFRESH_MS);
    return () => window.clearInterval(timer);
  }, [on]);
  return now;
}

function Sep() {
  return (
    <span className="srx-statusbar__sep" aria-hidden="true">
      |
    </span>
  );
}

function ViewControls({
  prefs,
  onViewChange,
  onShowTimesChange,
}: {
  prefs: ViewPrefs;
  onViewChange: (next: ViewChoice) => void;
  onShowTimesChange: (on: boolean) => void;
}) {
  const { t } = useTranslation();
  const { view, showTimes } = prefs;
  return (
    <>
      <div className="srx-statusbar__seg" role="group" aria-label={t("view.view")}>
        <button
          type="button"
          className="srx-statusbar__btn"
          aria-pressed={view.mode === "text"}
          onClick={() => onViewChange({ ...view, mode: "text" })}
        >
          {t("view.text")}
        </button>
        <button
          type="button"
          className="srx-statusbar__btn"
          aria-pressed={view.mode === "hex"}
          onClick={() => onViewChange({ ...view, mode: "hex" })}
        >
          {t("view.hex")}
        </button>
      </div>
      <Select
        auto
        className="srx-statusbar__select"
        aria-label={t("view.encoding")}
        value={view.charset}
        disabled={view.mode === "hex"}
        onChange={(e) => onViewChange({ ...view, charset: e.target.value as Charset })}
      >
        <option value="utf8">{t("view.utf8")}</option>
        <option value="gbk">{t("view.gbk")}</option>
      </Select>
      <button
        type="button"
        className="srx-statusbar__btn srx-statusbar__toggle"
        aria-pressed={showTimes}
        onClick={() => onShowTimesChange(!showTimes)}
      >
        <Icon name="clock" size={12} />
        {t("view.times")}
      </button>
    </>
  );
}

function Facts({ stats }: { stats: ConnectionStats }) {
  const { t } = useTranslation();
  const rx = t("shell.bar.rx", { size: formatBytes(stats.rxBytes) });
  const tx = t("shell.bar.tx", { size: formatBytes(stats.txBytes) });
  return (
    <div className="srx-statusbar__middle">
      <Sep />
      <span className="srx-statusbar__count" role="img" aria-label={rx} title={rx}>
        <Icon name="arrowDown" size={12} />
        {t("shell.bar.rxShort", { size: formatBytes(stats.rxBytes) })}
      </span>
      <span className="srx-statusbar__count" role="img" aria-label={tx} title={tx}>
        <Icon name="arrowUp" size={12} />
        {t("shell.bar.txShort", { size: formatBytes(stats.txBytes) })}
      </span>
    </div>
  );
}

/**
 * The bar along the bottom (DESIGN.md 3.1.15). With a selected tab it shows that
 * connection: state, target and connected time on the left, byte totals
 * in the middle, and on the right the view controls that used to sit
 * above the terminal, the terminal size and the session count. Without a tab it
 * shows the session count only. The permission mode, the model endpoint and the
 * write right do not exist yet, and a bar that names them would promise them.
 */
export function StatusBar({
  count,
  tab,
  stats,
  prefs,
  onViewChange,
  onShowTimesChange,
}: {
  count: number;
  /** The selected connection, or undefined on the welcome, home and device pages. */
  tab?: SessionView;
  stats: StatsStore;
  prefs: ViewPrefs;
  onViewChange: (next: ViewChoice) => void;
  onShowTimesChange: (on: boolean) => void;
}) {
  const { t } = useTranslation();
  const now = useClock(tab !== undefined);
  const sessions = count === 1 ? t("shell.sessionsOne") : t("shell.sessions", { count });
  if (tab === undefined) {
    return (
      <footer className="srx-statusbar" role="contentinfo" aria-label={t("shell.statusBar")}>
        <span className="srx-statusbar__right">{sessions}</span>
      </footer>
    );
  }
  const facts = stats.of(tab.connectionId);
  const since = facts.connectedSinceMs;
  const state = t(`shell.status.${tab.status}`);
  const size = t("shell.bar.size", { cols: facts.cols, rows: facts.rows });
  return (
    <footer className="srx-statusbar" role="contentinfo" aria-label={t("shell.statusBar")}>
      <div className="srx-statusbar__left">
        <StatusDot status={tab.status} />
        <span className="srx-statusbar__name">{tab.name}</span>
        <span className="srx-statusbar__target">{tab.target}</span>
        <span>{tab.status === "connected" && since !== null ? `${state} ${formatDuration(now - since)}` : state}</span>
      </div>
      <Facts stats={facts} />
      <div className="srx-statusbar__right">
        <ViewControls prefs={prefs} onViewChange={onViewChange} onShowTimesChange={onShowTimesChange} />
        {facts.cols !== null && facts.rows !== null && (
          <span title={size} aria-label={size} role="img">
            {facts.cols}×{facts.rows}
          </span>
        )}
        <span>{sessions}</span>
      </div>
    </footer>
  );
}
