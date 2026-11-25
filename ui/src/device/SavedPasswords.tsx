import "../theme/dialog.css";

import { useEffect, useId, useState } from "react";
import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";
import { deleteSshPassword, listSshPasswords, type SavedPasswordView } from "./api";

export interface SavedPasswordsApi {
  list: (deviceId: string) => Promise<SavedPasswordView[]>;
  remove: (deviceId: string, target: { user: string; host: string; port: number }) => Promise<void>;
}

const LIVE_API: SavedPasswordsApi = { list: listSshPasswords, remove: deleteSshPassword };

type Loaded = { kind: "loading" } | { kind: "failed" } | { kind: "ready"; rows: SavedPasswordView[] };

const label = (r: SavedPasswordView) => `${r.user}@${r.host}:${r.port}`;

/**
 * The "Saved SSH passwords" section of the device window (DESIGN.md 3.7,
 * ADR-0050): the `user@host:port` targets whose password was saved, each with
 * a Delete button. The password itself never reaches the window (RL-15). An
 * entry the store no longer has is marked and can still be deleted. Deleting
 * asks nothing: the next login simply asks for the password again.
 */
export function SavedPasswords({ deviceId, api = LIVE_API }: { deviceId: string; api?: SavedPasswordsApi }) {
  const { t } = useTranslation();
  const ids = useId();
  const [loaded, setLoaded] = useState<Loaded>({ kind: "loading" });
  const [deleteFailed, setDeleteFailed] = useState(false);

  useEffect(() => {
    let alive = true;
    api
      .list(deviceId)
      .then((rows) => alive && setLoaded({ kind: "ready", rows }))
      .catch(() => alive && setLoaded({ kind: "failed" }));
    return () => {
      alive = false;
    };
  }, [api, deviceId]);

  const remove = async (row: SavedPasswordView) => {
    setDeleteFailed(false);
    try {
      await api.remove(deviceId, { user: row.user, host: row.host, port: row.port });
      setLoaded((l) => (l.kind === "ready" ? { kind: "ready", rows: l.rows.filter((r) => r !== row) } : l));
    } catch {
      setDeleteFailed(true);
    }
  };

  return (
    <fieldset className="srx-nf__group" aria-labelledby={`${ids}-title`}>
      <div className="srx-nf__st">
        <h3 id={`${ids}-title`}>{t("savedPasswords.title")}</h3>
      </div>
      {loaded.kind === "loading" && <p className="srx-nf__hint">{t("savedPasswords.loading")}</p>}
      {loaded.kind === "failed" && <p role="alert">{t("savedPasswords.listFailed")}</p>}
      {loaded.kind === "ready" && loaded.rows.length === 0 && (
        <p className="srx-nf__hint">{t("savedPasswords.none")}</p>
      )}
      {loaded.kind === "ready" && loaded.rows.length > 0 && (
        <ul className="srx-saved">
          {loaded.rows.map((row) => (
            <li key={label(row)} className="srx-saved__row">
              <span className="srx-nf__mono">{label(row)}</span>
              {!row.stored && <span className="srx-saved__gone">{t("savedPasswords.notStored")}</span>}
              <button
                type="button"
                className="srx-saved__del"
                aria-label={t("savedPasswords.deleteLabel", { target: label(row) })}
                onClick={() => void remove(row)}
              >
                <Icon name="trash" size={13} />
                {t("savedPasswords.delete")}
              </button>
            </li>
          ))}
        </ul>
      )}
      {deleteFailed && <p role="alert">{t("savedPasswords.deleteFailed")}</p>}
    </fieldset>
  );
}
