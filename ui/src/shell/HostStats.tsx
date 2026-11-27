import "./shell.css";

import { useTranslation } from "react-i18next";

import { Icon, type IconName } from "../theme/Icon";
import { useHostStats } from "./useHostStats";

function Item({
  kind,
  icon,
  label,
  percent,
}: {
  kind: "cpu" | "gpu" | "memory";
  icon: IconName;
  label: string;
  percent: number;
}) {
  const shown = Math.min(100, Math.max(0, Math.round(percent)));
  return (
    <span className={`srx-host__item srx-host__item--${kind}`}>
      <Icon name={icon} size={13} />
      {label} {shown}%
      <span className="srx-host__bar" aria-hidden="true">
        <i style={{ width: `${shown}%` }} />
      </span>
    </span>
  );
}

/**
 * The load of this computer between the middle and right groups of the status bar
 * (DESIGN.md 3.1.15). An item whose value cannot be read is left out; with no value
 * at all the group is not drawn.
 */
export function HostStats() {
  const { t } = useTranslation();
  const sample = useHostStats();
  if (sample === null) {
    return null;
  }
  const { cpuPercent, gpuPercent, memoryPercent } = sample;
  if (cpuPercent === null && gpuPercent === null && memoryPercent === null) {
    return null;
  }
  return (
    <div className="srx-host" role="group" aria-label={t("shell.host.title")} title={t("shell.host.title")}>
      {cpuPercent !== null && <Item kind="cpu" icon="cpu" label={t("shell.host.cpu")} percent={cpuPercent} />}
      {gpuPercent !== null && <Item kind="gpu" icon="gpu" label={t("shell.host.gpu")} percent={gpuPercent} />}
      {memoryPercent !== null && (
        <Item kind="memory" icon="memory" label={t("shell.host.memory")} percent={memoryPercent} />
      )}
    </div>
  );
}
