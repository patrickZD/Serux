import "./shell.css";

import { useTranslation } from "react-i18next";

import type { ConnectionStatus } from "../ssh/api";

/**
 * A small dot for a connection's state (DESIGN.md 3.1.2). The color is one of
 * five theme variables, and the name is also in `aria-label`, so the state can
 * be read without telling colors apart. A reconnecting dot pulses, to tell it
 * from the grey of a closed one.
 */
export function StatusDot({ status }: { status: ConnectionStatus }) {
  const { t } = useTranslation();
  return (
    <span
      role="img"
      className={`srx-dot srx-dot--${status}`}
      data-status={status}
      aria-label={t(`shell.status.${status}`)}
    />
  );
}
