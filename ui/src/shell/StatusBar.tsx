import "./shell.css";

import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";
import { Select } from "../theme/Select";
import { formatBytes, type ConnectionStats, type StatsStore } from "../terminal/connectionStats";
import type { Charset, ViewChoice } from "../terminal/ViewSwitch";
import type { ViewPrefs } from "../terminal/viewPrefs";
import type { SessionView } from "./api";
import { HostStats } from "./HostStats";

/** The switch for the time column. A device connection and a local terminal both have one. */
function TimesSwitch({ showTimes, onChange }: { showTimes: boolean; onChange: (on: boolean) => void }) {
  const { t } = useTranslation();
  return (
    <button
      type="button"
      className="srx-statusbar__btn srx-statusbar__toggle"
      aria-pressed={showTimes}
      onClick={() => onChange(!showTimes)}
    >
      <Icon name="clock" size={13} />
      {t("view.times")}
    </button>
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
      <label className="srx-statusbar__field srx-statusbar__field--view">
        <Icon name="eye" size={13} />
        <Select
          auto
          className="srx-statusbar__select"
          aria-label={t("view.view")}
          value={view.mode}
          onChange={(e) => onViewChange({ ...view, mode: e.target.value as "text" | "hex" })}
        >
          <option value="text">{t("view.text")}</option>
          <option value="hex">{t("view.hex")}</option>
        </Select>
      </label>
      <label className="srx-statusbar__field srx-statusbar__field--encoding">
        <Icon name="type" size={13} />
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
      </label>
      <TimesSwitch showTimes={showTimes} onChange={onShowTimesChange} />
    </>
  );
}

function Facts({ stats }: { stats: ConnectionStats }) {
  const { t } = useTranslation();
  const rx = t("shell.bar.rx", { size: formatBytes(stats.rxBytes) });
  const tx = t("shell.bar.tx", { size: formatBytes(stats.txBytes) });
  return (
    <div className="srx-statusbar__facts">
      <span className="srx-statusbar__count srx-statusbar__rx" role="img" aria-label={rx} title={rx}>
        <Icon name="arrowDown" size={13} />
        {t("shell.bar.rxShort", { size: formatBytes(stats.rxBytes) })}
      </span>
      <span className="srx-statusbar__count srx-statusbar__tx" role="img" aria-label={tx} title={tx}>
        <Icon name="arrowUp" size={13} />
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
  const sessions = count === 1 ? t("shell.sessionsOne") : t("shell.sessions", { count });
  const sessionsView = (
    <span className="srx-statusbar__sessions">
      <Icon name="layers" size={13} />
      {sessions}
    </span>
  );
  if (tab === undefined) {
    return (
      <footer className="srx-statusbar" role="contentinfo" aria-label={t("shell.statusBar")}>
        <HostStats />
        <div className="srx-statusbar__right">{sessionsView}</div>
      </footer>
    );
  }
  const facts = stats.of(tab.connectionId);
  return (
    <footer className="srx-statusbar" role="contentinfo" aria-label={t("shell.statusBar")}>
      <Facts stats={facts} />
      <HostStats />
      <div className="srx-statusbar__right">
        {/* A local terminal is shown as UTF-8 text: no HEX view and no encoding to choose.
            Its time column is drawn like a device's, so it has the same switch. */}
        {tab.kind === "local" ? (
          <TimesSwitch showTimes={prefs.showTimes} onChange={onShowTimesChange} />
        ) : (
          <ViewControls prefs={prefs} onViewChange={onViewChange} onShowTimesChange={onShowTimesChange} />
        )}
        {sessionsView}
      </div>
    </footer>
  );
}
