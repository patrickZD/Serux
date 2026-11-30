import { useCallback, useState } from "react";
import { useTranslation } from "react-i18next";

import { checkExternalUrl } from "./externalLink";
import { openExternalUrl } from "./externalLinkApi";

/**
 * Where a person without a model service can get one: the home page of the
 * service the maintainer points to (2026-11-30). No query string, no tracking.
 * Setting the endpoint up is the person's own work.
 */
export const PLATFORM_URL = "https://aicodewith.ai/zh";

/**
 * A one-line pointer shown where an AI cannot be used yet. Serux sends no
 * request of its own: a click hands the address to the system browser, the same
 * way as any link (ADR-0047). The address is Serux's own, not model output, so
 * it opens without the question asked of an unknown source.
 */
export function PlatformHint({ open = openExternalUrl }: { open?: (href: string) => Promise<void> }) {
  const { t } = useTranslation();
  const [failed, setFailed] = useState(false);
  const activate = useCallback(() => {
    const check = checkExternalUrl(PLATFORM_URL);
    if (!check.ok) {
      setFailed(true);
      return;
    }
    setFailed(false);
    open(check.href).catch(() => setFailed(true));
  }, [open]);
  return (
    <p className="srx-ai__platform">
      <a
        role="link"
        tabIndex={0}
        className="srx-md__link srx-md__link--live"
        title={PLATFORM_URL}
        onClick={(e) => {
          e.preventDefault();
          activate();
        }}
        onKeyDown={(e) => {
          if (e.key === "Enter" || e.key === " ") {
            e.preventDefault();
            activate();
          }
        }}
      >
        <span className="srx-md__linktext">{t("ai.platform.hint")}</span>
      </a>
      <span role="status" aria-live="polite" className="srx-md__linkfail">
        {failed ? t("ai.link.failed") : ""}
      </span>
    </p>
  );
}
