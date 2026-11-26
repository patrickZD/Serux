import "../theme/dialog.css";

import { useEffect, useId, useState } from "react";
import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";
import { deleteLoginPassword, listLoginPasswords, type SavedLoginView } from "./api";

export interface SavedLoginsApi {
  list: (deviceId: string) => Promise<SavedLoginView[]>;
  remove: (deviceId: string, user: string) => Promise<void>;
}

const LIVE_API: SavedLoginsApi = { list: listLoginPasswords, remove: deleteLoginPassword };

type Loaded = { kind: "loading" } | { kind: "failed" } | { kind: "ready"; rows: SavedLoginView[] };

/**
 * The "Saved serial login passwords" section of the device window (ADR-0051): the
 * user names whose password was saved, each with a Delete button. The password
 * never reaches the window (RL-15). An entry the store no longer has is marked and
 * can still be deleted. Deleting asks nothing: the next login simply asks again.
 */
export function SavedLogins({ deviceId, api = LIVE_API }: { deviceId: string; api?: SavedLoginsApi }) {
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

  const remove = async (row: SavedLoginView) => {
    setDeleteFailed(false);
    try {
      await api.remove(deviceId, row.user);
      setLoaded((l) => (l.kind === "ready" ? { kind: "ready", rows: l.rows.filter((r) => r !== row) } : l));
    } catch {
      setDeleteFailed(true);
    }
  };

  return (
    <fieldset className="srx-nf__group" aria-labelledby={`${ids}-title`}>
      <div className="srx-nf__st">
        <h3 id={`${ids}-title`}>{t("savedLogins.title")}</h3>
      </div>
      {loaded.kind === "loading" && <p className="srx-nf__hint">{t("savedPasswords.loading")}</p>}
      {loaded.kind === "failed" && <p role="alert">{t("savedPasswords.listFailed")}</p>}
      {loaded.kind === "ready" && loaded.rows.length === 0 && (
        <p className="srx-nf__hint">{t("savedLogins.none")}</p>
      )}
      {loaded.kind === "ready" && loaded.rows.length > 0 && (
        <ul className="srx-saved">
          {loaded.rows.map((row) => (
            <li key={row.user} className="srx-saved__row">
              <span className="srx-nf__mono">{row.user}</span>
              {!row.stored && <span className="srx-saved__gone">{t("savedPasswords.notStored")}</span>}
              <button
                type="button"
                className="srx-saved__del"
                aria-label={t("savedLogins.deleteLabel", { user: row.user })}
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
