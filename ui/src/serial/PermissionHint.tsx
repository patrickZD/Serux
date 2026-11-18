import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

import { permissionHint, type PermissionHintView } from "./api";

type CopyState = "idle" | "copied" | "failed";

/**
 * What to do when Linux refuses to open a serial port (F-SER-09, AC-15). The
 * backend decides whether there is a hint and builds the command, so the page
 * only shows it. It renders nothing where the hint does not apply, or when it
 * cannot be fetched: a missing hint must not look like an error of its own.
 */
export function PermissionHint() {
  const { t } = useTranslation();
  const [hint, setHint] = useState<PermissionHintView | null>(null);
  const [copy, setCopy] = useState<CopyState>("idle");

  useEffect(() => {
    let alive = true;
    permissionHint()
      .then((value) => {
        if (alive) {
          setHint(value);
        }
      })
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, []);

  if (hint === null) {
    return null;
  }

  const copyCommand = () => {
    navigator.clipboard
      .writeText(hint.command)
      .then(() => setCopy("copied"))
      .catch(() => setCopy("failed"));
  };

  return (
    <div role="note">
      <p>{t("serialPermission.explain")}</p>
      <pre>
        <code>{hint.command}</code>
      </pre>
      {hint.needsRelogin && <p>{t("serialPermission.relogin")}</p>}
      <button type="button" onClick={copyCommand}>
        {t("serialPermission.copy")}
      </button>
      {copy === "copied" && <span>{t("serialPermission.copied")}</span>}
      {copy === "failed" && <span>{t("serialPermission.copyFailed")}</span>}
    </div>
  );
}
