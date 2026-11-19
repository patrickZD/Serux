import "./shell.css";

import { useTranslation } from "react-i18next";

/**
 * The bar along the bottom (DESIGN.md 3.1). In v0.1 it says how many sessions are
 * open and nothing else: the permission mode, the model endpoint and the write
 * right do not exist yet, and a bar that names things that are not there would
 * promise them (t35-split, T35e does not do).
 */
export function StatusBar({ count }: { count: number }) {
  const { t } = useTranslation();
  return (
    <footer className="srx-statusbar" role="contentinfo" aria-label={t("shell.statusBar")}>
      <span>{count === 1 ? t("shell.sessionsOne") : t("shell.sessions", { count })}</span>
    </footer>
  );
}
