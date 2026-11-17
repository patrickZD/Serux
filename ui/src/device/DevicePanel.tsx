import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

import { TagManager } from "../tags/TagManager";
import { TagPillRow } from "../tags/TagPill";
import {
  createDevice,
  deleteDevice,
  getCatalog,
  updateDevice,
  type Catalog,
  type DeviceForm as DeviceFormData,
  type DeviceView,
} from "./api";
import { DeviceForm } from "./DeviceForm";

type Mode = { kind: "list" } | { kind: "new" } | { kind: "edit"; device: DeviceView };

/**
 * Device management: the list, the new and edit form, and the tag library
 * (mockup figure 5, F-DEV-01, F-DEV-06). A load failure is shown as an error and
 * never as an empty list, because an empty list looks like "no data" and invites
 * the user to create what is already there.
 */
export function DevicePanel() {
  const { t } = useTranslation();
  const [catalog, setCatalog] = useState<Catalog | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [mode, setMode] = useState<Mode>({ kind: "list" });
  const [tab, setTab] = useState<"devices" | "tags">("devices");
  const [deleting, setDeleting] = useState<DeviceView | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let alive = true;
    getCatalog()
      .then((value) => {
        if (alive) setCatalog(value);
      })
      .catch((reason: unknown) => {
        if (alive) setLoadError(reason instanceof Error ? reason.message : String(reason));
      });
    return () => {
      alive = false;
    };
  }, []);

  if (loadError !== null) {
    return (
      <div role="alert">
        {t("device.loadFailed")} {loadError}
      </div>
    );
  }
  if (catalog === null) {
    return <p>{t("device.loading")}</p>;
  }

  const tagById = new Map(catalog.tags.map((tag) => [tag.id, tag]));

  const save = async (form: DeviceFormData) => {
    const next =
      mode.kind === "edit" ? await updateDevice(mode.device.id, form) : await createDevice(form);
    setCatalog(next);
    setMode({ kind: "list" });
  };

  const confirmDelete = (device: DeviceView) => {
    setError(null);
    deleteDevice(device.id)
      .then(setCatalog)
      .catch((reason: unknown) => {
        setError(reason instanceof Error ? reason.message : String(reason));
      })
      .finally(() => setDeleting(null));
  };

  if (mode.kind !== "list") {
    return (
      <DeviceForm
        catalog={catalog}
        initial={mode.kind === "edit" ? mode.device : undefined}
        onSubmit={save}
        onCancel={() => setMode({ kind: "list" })}
      />
    );
  }

  return (
    <section>
      <h2>{t("device.panelTitle")}</h2>
      <div role="tablist">
        <button
          type="button"
          role="tab"
          aria-selected={tab === "devices"}
          onClick={() => setTab("devices")}
        >
          {t("device.tabDevices")}
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={tab === "tags"}
          onClick={() => setTab("tags")}
        >
          {t("device.tabTags")}
        </button>
      </div>
      {error !== null && <div role="alert">{error}</div>}

      {tab === "tags" ? (
        <TagManager catalog={catalog} onChange={setCatalog} />
      ) : (
        <>
          <button type="button" onClick={() => setMode({ kind: "new" })}>
            {t("device.newDevice")}
          </button>
          {catalog.devices.length === 0 ? (
            <p>{t("device.noDevices")}</p>
          ) : (
            <ul>
              {catalog.devices.map((device) => (
                <li key={device.id}>
                  <strong>{device.name}</strong>
                  {(device.modelNo !== null || device.softwareVersion !== null) && (
                    <span>
                      {" "}
                      {[device.modelNo, device.softwareVersion].filter((v) => v !== null).join(" · ")}
                    </span>
                  )}
                  <TagPillRow
                    tags={device.tags.flatMap((id) => {
                      const tag = tagById.get(id);
                      return tag === undefined ? [] : [tag];
                    })}
                  />
                  <button
                    type="button"
                    aria-label={t("device.editDevice", { name: device.name })}
                    onClick={() => setMode({ kind: "edit", device })}
                  >
                    ✎
                  </button>
                  <button
                    type="button"
                    aria-label={t("device.deleteDevice", { name: device.name })}
                    onClick={() => setDeleting(device)}
                  >
                    ×
                  </button>
                </li>
              ))}
            </ul>
          )}
        </>
      )}

      {deleting !== null && (
        <div role="alertdialog" aria-modal="true">
          <p>{t("device.deleteQuestion", { name: deleting.name })}</p>
          <button type="button" onClick={() => setDeleting(null)}>
            {t("device.cancel")}
          </button>
          <button type="button" onClick={() => confirmDelete(deleting)}>
            {t("device.confirmDelete")}
          </button>
        </div>
      )}
    </section>
  );
}
